//! The e-mail inbox (screen 9 of the rewrite). It is drawn like the list of `DrawMailScreen`
//! (`0x1004ffd0`, the championship e-mail); that of `FUN_100564e0` (Le Mans) is the same and only
//! the blink time changes. It is not a menu: it has neither the yellow title nor the clock; it has
//! the background `laptop.f24` (id 72), the footer strip and, in original pixels (640×480), the
//! list in the `fontemail` font.
//!
//! It also draws the open e-mail (the letter, its buttons and the *Sign for Team* question).

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::frontend_flows::sprite_per_name;
use lm24_data::car_table::CarTable;
use lm24_engine::frontend::{self, Menus, VISIBLE_EMAILS};
use std::collections::HashMap;

use crate::menus::{menus_area, Backgrounds, AppMenus, MenuRoot};
use crate::lmf_text::{self, MenuFonts, Line};
use crate::Game;

/// How many pieces the screen may have at once (title, 6×3 lines, 2 arrows, texts, cursor and
/// footer).
const PIECES: usize = 28;
/// The yellow of the selected one and of the new season sentence.
pub const YELLOW: [u8; 3] = [0xff, 0xff, 0x00];
/// The grey of the unread e-mails and of the instruction.
pub const LIGHT: [u8; 3] = [0xdd, 0xdd, 0xdd];
/// The grey of the read e-mails.
pub const READ: [u8; 3] = [0x88, 0x88, 0x88];
/// The white of the title.
pub const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
/// The blink of screen 9 (`0x10056130`): the cursor turns on above 0.25 s and the clock goes back
/// to 0 above 0.5 s.
pub const BLINK_LIST: (f32, f32) = (0.25, 0.5);

/// What is drawn, in original pixels. The order of the list is the drawing order.
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// A text placed at `x` by the side given in `align`.
    Text {
        text: String,
        font: u8,
        color: [u8; 3],
        x: i32,
        y: i32,
        align: Align,
    },
    /// A sprite of the `.pck` by name, without the black pixels.
    Sprite { name: &'static str, x: i32, y: i32 },
    /// An arrow: ▲ (`to_top`) or ▼, inside the given rectangle.
    Arrow {
        to_top: bool,
        x: i32,
        y: i32,
        l: i32,
        a: i32,
    },
    /// The cursor: 1 pixel wide, after the text `after_of` that starts at `x`.
    Cursor { after_of: String, x: i32, y: i32 },
    /// A line of the letter appearing: the text at `(x, y)` without the pixels from `from` to
    /// `until`, hidden by the curtain.
    Reveal {
        text: String,
        color: [u8; 3],
        x: i32,
        y: i32,
        from: i32,
        until: i32,
    },
}

/// By which side a text is placed at its `x`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    /// Centred (`FUN_100111f0`).
    Center,
    Right,
}

fn t(english: &str, language: u8) -> String {
    crate::translations::translate(english, language)
}

/// The name of `team` in the car table (without a table: `Team <n>`).
pub fn team_name(table: Option<&CarTable>, team: u8) -> String {
    table
        .and_then(|t| t.car(team as u32))
        .map(|c| c.team.clone())
        .unwrap_or_else(|| format!("Team {team}"))
}

/// Does the yellow sentence appear? Without a team (`trailer+0x08 == 0`) and with none of the last
/// 2 e-mails of class 3.
pub fn show_new_season(menus: &Menus) -> bool {
    let c = &menus.campaign;
    c.player_team == 0 && c.emails.iter().rev().take(2).all(|e| e.class != 3)
}

/// The drawing of the inbox in this frame (without the background and the footer strip); `clock` is
/// the blink.
pub fn scene(menus: &Menus, table: Option<&CarTable>, clock: f32) -> Vec<Element> {
    let language = menus.options.language;
    let c = &menus.campaign;
    let font = lmf_text::EMAIL_FONT;
    let text = |text: String, color, x, y| Element::Text {
        text,
        font,
        color,
        x,
        y,
        align: Align::Left,
    };
    let mut v = vec![text(t("E-mail", language), WHITE, 130, 42)];
    let n = c.emails.len();
    // The list does not wrap: only the lines `first_visible..n` (at most 6).
    for k in 0..VISIBLE_EMAILS.min(n.saturating_sub(c.first_visible)) {
        let i = c.first_visible + k;
        let e = &c.emails[i];
        let y = 75 + 18 * k as i32;
        let color = if i == c.selected {
            YELLOW
        } else if e.read {
            READ
        } else {
            LIGHT
        };
        v.push(Element::Sprite {
            name: if e.read { "envo.f24" } else { "envc.f24" },
            x: 150,
            y,
        });
        v.push(text(team_name(table, e.team), color, 172, y));
        v.push(text(e.subject.clone(), color, 360, y));
    }
    if n > VISIBLE_EMAILS && c.first_visible + VISIBLE_EMAILS < n {
        v.push(Element::Arrow {
            to_top: false,
            x: 153,
            y: 183,
            l: 10,
            a: 6,
        });
    }
    if c.first_visible != 0 {
        v.push(Element::Arrow {
            to_top: true,
            x: 153,
            y: 70,
            l: 12,
            a: 7,
        });
    }
    let instruction = t("Press Enter to read highlighted message.", language);
    v.push(text(instruction.clone(), LIGHT, 130, 225));
    if clock > BLINK_LIST.0 {
        v.push(Element::Cursor {
            after_of: instruction,
            x: 130,
            y: 225,
        });
        if show_new_season(menus) {
            let (a, b) = (t("New Season", language), t("Sign for Team", language));
            let sentence = if language == 3 {
                format!("¡{a}, {b}!")
            } else {
                format!("{a}, {b}!")
            };
            v.push(text(sentence, YELLOW, 130, 210));
        }
    }
    let footer = |text: String, x, align| Element::Text {
        text,
        font: lmf_text::BIG_FONT,
        color: WHITE,
        x,
        y: 462,
        align,
    };
    v.push(footer(t("Up/Down - Cycle", language), 30, Align::Left));
    v.push(footer(t("Enter - Select", language), 610, Align::Right));
    v
}


/// Where the 110 letters are in `frontend.dll`, per language (EN, FR, DE, ES, IT, PT), as the
/// original's start-up fills them.
pub const CARD_ADDRESSES: [[u32; 6]; 110] = [
    [
        0x1008465c, 0x10084610, 0x100845b0, 0x10084558, 0x10084500, 0x100844a8,
    ],
    [
        0x10084418, 0x100843a4, 0x10084310, 0x10084278, 0x100841d8, 0x10084148,
    ],
    [
        0x10084058, 0x10083fac, 0x10083ee8, 0x10083e34, 0x10083d64, 0x10083c74,
    ],
    [
        0x10083bbc, 0x10083b00, 0x10083a4c, 0x10083990, 0x100838e0, 0x10083828,
    ],
    [
        0x100837b0, 0x10083754, 0x100836d8, 0x10083660, 0x100835f0, 0x10083578,
    ],
    [
        0x100834b0, 0x100833ec, 0x10083338, 0x10083284, 0x100831b4, 0x100830e4,
    ],
    [
        0x1008308c, 0x10083040, 0x10082ff4, 0x10082f94, 0x10082f38, 0x10082edc,
    ],
    [
        0x10082e30, 0x10082d88, 0x10082cf8, 0x10082c4c, 0x10082bb0, 0x10082b08,
    ],
    [
        0x10082a5c, 0x100829d0, 0x1008293c, 0x10082898, 0x100827f4, 0x10082754,
    ],
    [
        0x100826b4, 0x10082648, 0x100825bc, 0x1008251c, 0x1008248c, 0x100823e8,
    ],
    [
        0x1008233c, 0x1008229c, 0x100821f8, 0x10082158, 0x100820b4, 0x1008200c,
    ],
    [
        0x10081f48, 0x10081e8c, 0x10081de0, 0x10081d20, 0x10081c74, 0x10081bc0,
    ],
    [
        0x10081b2c, 0x10081aac, 0x10081a28, 0x10081994, 0x1008190c, 0x10081888,
    ],
    [
        0x100817e4, 0x1008175c, 0x100816c8, 0x10081620, 0x10081588, 0x100814f0,
    ],
    [
        0x10081464, 0x100813e8, 0x10081354, 0x100812cc, 0x10081224, 0x10081190,
    ],
    [
        0x10081114, 0x10084610, 0x100845b0, 0x10084558, 0x10084500, 0x100844a8,
    ],
    [
        0x10081080, 0x10081000, 0x10080f74, 0x10080edc, 0x10080e4c, 0x10080dac,
    ],
    [
        0x10080d08, 0x10080c84, 0x10080bf0, 0x10080b48, 0x10080aa4, 0x10080a00,
    ],
    [
        0x1008097c, 0x10080908, 0x100808a0, 0x10080828, 0x100807ac, 0x10080740,
    ],
    [
        0x1008067c, 0x100805bc, 0x10080524, 0x10080460, 0x100803b0, 0x100802ec,
    ],
    [
        0x10080248, 0x10082d88, 0x10082cf8, 0x10082c4c, 0x10082bb0, 0x10082b08,
    ],
    [
        0x100801b0, 0x10080128, 0x10080094, 0x10080010, 0x1007ff84, 0x1007ff08,
    ],
    [
        0x1007feac, 0x1007fe34, 0x1007fdd8, 0x1007fd6c, 0x1007fd08, 0x1007fc94,
    ],
    [
        0x1007fc28, 0x1007fbb0, 0x1007fb1c, 0x1007fa90, 0x1007fa18, 0x1007f990,
    ],
    [
        0x1007f930, 0x1007f8b4, 0x1007f84c, 0x1007f7e4, 0x1007f780, 0x1007f720,
    ],
    [
        0x1007f680, 0x1007f5ec, 0x1007f554, 0x1007f4c4, 0x1007f438, 0x1007f3a4,
    ],
    [
        0x1007f348, 0x1007f2d8, 0x1007f26c, 0x1007f200, 0x1007f194, 0x1007f13c,
    ],
    [
        0x1007f090, 0x1007efd8, 0x1007ef1c, 0x1007ee70, 0x1007edd0, 0x1007ed34,
    ],
    [
        0x1007eca0, 0x10080128, 0x1007ec0c, 0x10080010, 0x1007eb80, 0x1007eb04,
    ],
    [
        0x1007f930, 0x1007f8b4, 0x1007f84c, 0x1007f7e4, 0x1007f780, 0x1007f720,
    ],
    [
        0x1007ea90, 0x1007ea04, 0x1007e974, 0x1007e8e4, 0x1007e870, 0x1007e7f0,
    ],
    [
        0x1007e794, 0x1007f8b4, 0x1007f84c, 0x1007f7e4, 0x1007f780, 0x1007f720,
    ],
    [
        0x1007e6f8, 0x1007f5ec, 0x1007f554, 0x1007f4c4, 0x1007f438, 0x1007f3a4,
    ],
    [
        0x1007e688, 0x1007f8b4, 0x1007f84c, 0x1007f7e4, 0x1007f780, 0x1007f720,
    ],
    [
        0x1007e5dc, 0x1007e528, 0x1007e470, 0x1007e3cc, 0x1007e334, 0x1007e2a0,
    ],
    [
        0x1007e21c, 0x1007ea04, 0x1007e974, 0x1007e8e4, 0x1007e870, 0x1007e7f0,
    ],
    [
        0x1007e1a4, 0x1007ea04, 0x1007e974, 0x1007e8e4, 0x1007e870, 0x1007e7f0,
    ],
    [
        0x1007e138, 0x1007e0cc, 0x1007e068, 0x1007e004, 0x1007df98, 0x1007df34,
    ],
    [
        0x1007df00, 0x1007dec0, 0x1007de84, 0x1007de50, 0x1007de14, 0x1007ddcc,
    ],
    [
        0x1007dd7c, 0x1007dd0c, 0x1007dca8, 0x1007dc50, 0x1007dbf4, 0x1007db94,
    ],
    [
        0x1007db60, 0x1007dec0, 0x1007de84, 0x1007de50, 0x1007de14, 0x1007ddcc,
    ],
    [
        0x1007db50, 0x1007db2c, 0x1007db14, 0x1007dae0, 0x1007daf4, 0x1007dacc,
    ],
    [
        0x1007da6c, 0x1007da08, 0x1007d9a8, 0x1007d950, 0x1007d8fc, 0x1007d8a0,
    ],
    [
        0x1007d824, 0x1007d7bc, 0x1007d754, 0x1007d6e8, 0x1007d660, 0x1007d5e0,
    ],
    [
        0x1007d558, 0x1007d4c8, 0x1007d440, 0x1007d3b4, 0x1007d32c, 0x1007d298,
    ],
    [
        0x1007d208, 0x1007d16c, 0x1007d0d4, 0x1007d03c, 0x1007cf9c, 0x1007cf04,
    ],
    [
        0x1007ce54, 0x1007cdb4, 0x1007cd2c, 0x1007d03c, 0x1007cca0, 0x1007cc04,
    ],
    [
        0x1007cb68, 0x1007caec, 0x1007ca64, 0x1007c9e0, 0x1007c96c, 0x1007c8d0,
    ],
    [
        0x1007c820, 0x1007c784, 0x1007c6e0, 0x1007c62c, 0x1007c570, 0x1007c4b8,
    ],
    [
        0x1007c440, 0x1007c3c4, 0x1007c364, 0x1007c2e8, 0x1007c254, 0x1007c1d4,
    ],
    [
        0x1007c11c, 0x1007c044, 0x1007bf7c, 0x1007bef8, 0x1007be54, 0x1007bda8,
    ],
    [
        0x1007bd14, 0x1007bc70, 0x1007bbd4, 0x1007bb44, 0x1007babc, 0x1007ba28,
    ],
    [
        0x1007b984, 0x1007b8d4, 0x1007b838, 0x1007b7a4, 0x1007b6fc, 0x1007b65c,
    ],
    [
        0x1007b5dc, 0x1007b568, 0x1007b4fc, 0x1007b490, 0x1007b3f4, 0x1007b37c,
    ],
    [
        0x1007b2dc, 0x1007b250, 0x1007b1dc, 0x1007b138, 0x1007b080, 0x1007afe0,
    ],
    [
        0x1007af4c, 0x1007aeb4, 0x1007ae1c, 0x1007ad98, 0x1007acf8, 0x1007ac70,
    ],
    [
        0x1007abdc, 0x1007ab4c, 0x1007aa9c, 0x1007aa0c, 0x1007a974, 0x1007a8cc,
    ],
    [
        0x1007a82c, 0x1007a784, 0x1007a6e8, 0x1007a660, 0x1007a5c4, 0x1007a53c,
    ],
    [
        0x1007a500, 0x1007a4c8, 0x1007a46c, 0x1007a420, 0x1007a3dc, 0x1007a39c,
    ],
    [
        0x1007a350, 0x1007a304, 0x1007a298, 0x1007a240, 0x1007a1f0, 0x1007a19c,
    ],
    [
        0x1007a160, 0x1007a10c, 0x1007a0bc, 0x1007a07c, 0x1007a034, 0x10079fe8,
    ],
    [
        0x10079fa4, 0x10079f60, 0x10079f20, 0x10079ed8, 0x10079e88, 0x10079e48,
    ],
    [
        0x10079de8, 0x10079d90, 0x10079d2c, 0x10079cd0, 0x10079c6c, 0x10079c14,
    ],
    [
        0x10079bb8, 0x10079b54, 0x10079b08, 0x10079aa8, 0x10079a4c, 0x100799f4,
    ],
    [
        0x100799c0, 0x10079998, 0x10079958, 0x10079920, 0x100798e8, 0x100798b0,
    ],
    [
        0x10079868, 0x10079820, 0x100797d8, 0x1007978c, 0x10079734, 0x100796e0,
    ],
    [
        0x10079618, 0x1007956c, 0x100794c0, 0x100793e4, 0x1007930c, 0x1007923c,
    ],
    [
        0x100791b4, 0x10079134, 0x100790b4, 0x10079044, 0x10078fc0, 0x10078f4c,
    ],
    [
        0x10078ee0, 0x10078e90, 0x10078e14, 0x10078da0, 0x10078d2c, 0x10078cb8,
    ],
    [
        0x10078bf8, 0x10078b50, 0x10078aa0, 0x100789ec, 0x10078930, 0x10078878,
    ],
    [
        0x100787fc, 0x10078790, 0x10078724, 0x100786b8, 0x1007861c, 0x10078598,
    ],
    [
        0x10078504, 0x100784a0, 0x10078434, 0x100783c4, 0x1007835c, 0x100782e8,
    ],
    [
        0x10078234, 0x100781a0, 0x100780f8, 0x10078054, 0x10077fb0, 0x10077f04,
    ],
    [
        0x10077e58, 0x10077ddc, 0x10077d54, 0x10077cd0, 0x10077c2c, 0x10077b88,
    ],
    [
        0x10077b0c, 0x10077aac, 0x10077a30, 0x100779c0, 0x10077924, 0x100778ac,
    ],
    [
        0x100777c0, 0x100776c8, 0x100775dc, 0x100774fc, 0x10077434, 0x10077360,
    ],
    [
        0x100772f0, 0x10077294, 0x1007722c, 0x100771d0, 0x10077174, 0x1007710c,
    ],
    [
        0x10077040, 0x10076f64, 0x10076e8c, 0x10076dcc, 0x10076ce4, 0x10076c10,
    ],
    [
        0x10076b20, 0x10076a70, 0x100769cc, 0x100768fc, 0x10076828, 0x10076750,
    ],
    [
        0x100766c8, 0x1007663c, 0x100765b4, 0x10076538, 0x100764ac, 0x10076424,
    ],
    [
        0x10082e30, 0x10082d88, 0x10082cf8, 0x10082c4c, 0x10082bb0, 0x10082b08,
    ],
    [
        0x10082a5c, 0x100829d0, 0x1008293c, 0x10082898, 0x100827f4, 0x10082754,
    ],
    [
        0x10076384, 0x10082648, 0x100825bc, 0x1008251c, 0x1008248c, 0x100762e4,
    ],
    [
        0x1008233c, 0x1008229c, 0x100821f8, 0x10082158, 0x100820b4, 0x1008200c,
    ],
    [
        0x10081f48, 0x10081e8c, 0x10081de0, 0x10081d20, 0x10081c74, 0x10076234,
    ],
    [
        0x10081b2c, 0x10081aac, 0x10081a28, 0x10081994, 0x1008190c, 0x10081888,
    ],
    [
        0x100817e4, 0x1008175c, 0x100816c8, 0x10081620, 0x10081588, 0x100814f0,
    ],
    [
        0x10081464, 0x100813e8, 0x10081354, 0x100812cc, 0x10081224, 0x10081190,
    ],
    [
        0x10081114, 0x10084610, 0x100845b0, 0x10084558, 0x10084500, 0x100844a8,
    ],
    [
        0x1007e138, 0x1007e0cc, 0x1007e068, 0x1007e004, 0x1007df98, 0x1007df34,
    ],
    [
        0x1007df00, 0x1007dec0, 0x1007de84, 0x1007de50, 0x1007de14, 0x1007ddcc,
    ],
    [
        0x1007dd7c, 0x1007dd0c, 0x1007dca8, 0x1007dc50, 0x1007dbf4, 0x1007db94,
    ],
    [
        0x1007db60, 0x1007dec0, 0x1007de84, 0x1007de50, 0x1007de14, 0x1007ddcc,
    ],
    [
        0x1007db50, 0x1007db2c, 0x1007db14, 0x1007dae0, 0x1007daf4, 0x1007dacc,
    ],
    [
        0x1007da6c, 0x1007da08, 0x1007d9a8, 0x1007d950, 0x1007d8fc, 0x1007d8a0,
    ],
    [
        0x1007d824, 0x1007d7bc, 0x1007d754, 0x1007d6e8, 0x1007d660, 0x1007d5e0,
    ],
    [
        0x100761d8, 0x1007615c, 0x100760ec, 0x1007607c, 0x1007600c, 0x10075f90,
    ],
    [
        0x10075c28, 0x10075b3c, 0x10075a6c, 0x100759a0, 0x100758e4, 0x10075830,
    ],
    [
        0x100757a4, 0x10075740, 0x10075684, 0x10075604, 0x10075550, 0x100754c0,
    ],
    [
        0x100753dc, 0x100752e4, 0x100751d0, 0x100750f4, 0x10074ff0, 0x10074f0c,
    ],
    [
        0x10073f44, 0x10073e74, 0x10073d94, 0x10073cdc, 0x10073c30, 0x10073b7c,
    ],
    [
        0x10073ad8, 0x10073a30, 0x1007395c, 0x10073898, 0x100737f8, 0x1007375c,
    ],
    [
        0x10073670, 0x10073578, 0x10073464, 0x1007336c, 0x10073270, 0x10073174,
    ],
    [
        0x10073050, 0x10072f20, 0x10072de4, 0x10072cb4, 0x10072bb4, 0x10072aa0,
    ],
    [
        0x100729c4, 0x100728d0, 0x100727c4, 0x100726d8, 0x100725f8, 0x1007250c,
    ],
    [
        0x10072430, 0x10072328, 0x10072234, 0x10072140, 0x10072060, 0x10071f88,
    ],
    [
        0x10075f28, 0x10075ea8, 0x10075e30, 0x10075dac, 0x10075d28, 0x10075cc0,
    ],
    [
        0x10074e68, 0x10074da4, 0x10074ccc, 0x10074c18, 0x10074b4c, 0x10074aa0,
    ],
    [
        0x100749d0, 0x1007490c, 0x10074810, 0x10074740, 0x10074640, 0x10074570,
    ],
    [
        0x10074498, 0x100743a0, 0x10074290, 0x100741dc, 0x100740bc, 0x10073ff4,
    ],
];

/// The letters read from the `.dll`: `[card][language]`.
pub type Cards = Vec<[String; 6]>;

/// Reads the 110 letters of `frontend.dll` (`None` if any is missing).
pub fn dll_cards(dll: &[u8]) -> Option<Cards> {
    let s = crate::translations::sections(dll)?;
    CARD_ADDRESSES
        .iter()
        .map(|card| {
            let v: Option<Vec<String>> = card
                .iter()
                .map(|&a| crate::translations::text_in_address(dll, &s, a, 299))
                .collect();
            v.map(|v| v.try_into().expect("6 languages"))
        })
        .collect()
}

/// The lines of the letter of an e-mail: those of the `.sav` if it has them; else the drawn letter
/// with the markers replaced.
pub fn email_body(
    e: &frontend::Email,
    cards: Option<&Cards>,
    table: Option<&CarTable>,
    player: &str,
    language: u8,
) -> Vec<String> {
    if !e.body.is_empty() {
        return e.body.clone();
    }
    let Some(sentence) = e.model.and_then(|k| cards?.get(k as usize)) else {
        return Vec::new();
    };
    frontend::card_body(
        &sentence[(language as usize).min(5)],
        &team_name(table, e.team),
        player,
        e.team,
    )
}

/// The 1st pixel of the letter and the step between lines: the 1st line at (150, 95); the next ones
/// 4 pixels to the left.
pub const CARD_CORNER: (i32, i32) = (150, 95);
/// The width of the curtain that hides each line while it appears (`FUN_10012b50`, `0x159`).
pub const CURTAIN_WIDTH: i32 = 0x159;
/// The height of the `fontemail` (the curtain covers one line).
pub const LINE_HEIGHT: i32 = 18;

/// The `x` of each button (centred at y 225), by the number of buttons (`FUN_1004ed60`).
pub fn button_xs(n: usize) -> &'static [i32] {
    match n {
        3 => &[190, 330, 470],
        2 => &[180, 460],
        _ => &[320],
    }
}

/// Does the class of the e-mail have buttons drawn (`FUN_1004ed60`)?
pub fn draw_buttons(class: u8) -> bool {
    matches!(class, 0..=4 | 6 | 8..=15)
}

/// The curtain after `dt` seconds (`FUN_1004ed60`): each line starts covered (1.0) and uncovers in
/// turn.
pub fn advance_curtain(t: &mut [f32; frontend::CARD_LINES], n: usize, dt: f32) -> bool {
    let n = n.min(t.len());
    if n == 0 || t[n - 1] <= 0.0 {
        return false;
    }
    t[0] -= dt;
    for i in 1..n {
        if t[i - 1] <= 0.1 {
            t[i] -= dt;
        }
    }
    for x in t.iter_mut() {
        *x = x.max(0.0);
    }
    t[n - 1] > 0.0
}

/// Did the letter change (opened from the list, or signing replaces the offer by *Welcome
/// Aboard!*)? If so, the curtain restarts.
pub fn card_changed(before: Option<(usize, u8, u8)>, now: (usize, u8, u8)) -> bool {
    before != Some(now)
}

/// The drawing of the open e-mail in this frame; `curtain` is how much is left to uncover in each
/// line.
pub fn open_scene(
    menus: &Menus,
    table: Option<&CarTable>,
    body: &[String],
    curtain: &[f32],
) -> Vec<Element> {
    let language = menus.options.language;
    let font = lmf_text::EMAIL_FONT;
    let text = |text: String, color, x, y, align| Element::Text {
        text,
        font,
        color,
        x,
        y,
        align,
    };
    let mut v = vec![text(
        t("E-mail", language),
        WHITE,
        130,
        42,
        Align::Left,
    )];
    if let Some(e) = menus.campaign.current_email() {
        v.push(Element::Sprite {
            name: "envo.f24",
            x: 150,
            y: 75,
        });
        v.push(text(
            team_name(table, e.team),
            WHITE,
            172,
            75,
            Align::Left,
        ));
    }
    let (x0, y0) = CARD_CORNER;
    // The curtain only has `CARD_LINES` lines: the rest of the body is not drawn.
    for (i, line) in body.iter().take(frontend::CARD_LINES).enumerate() {
        let y = y0 + LINE_HEIGHT * i as i32;
        let x = if i == 0 { x0 } else { x0 - 4 };
        // `FUN_10012b50` mode 1 (`0x10012c57`): `l = ftol((0x159 + 5) × f)`, and the black ends at
        // `x0 + 0x159 + 5`.
        let f = curtain.get(i).copied().unwrap_or(0.0);
        let l = ((CURTAIN_WIDTH + 5) as f32 * f) as i32;
        if l > 0 {
            let until = x0 + CURTAIN_WIDTH + 5;
            v.push(Element::Reveal {
                text: line.clone(),
                color: READ,
                x,
                y,
                from: until - l,
                until,
            });
        } else {
            v.push(text(line.clone(), READ, x, y, Align::Left));
        }
    }
    let items = menus.items();
    let sel = menus.block().selected;
    let draw = menus
        .campaign
        .current_email()
        .is_none_or(|e| draw_buttons(e.class));
    let n_buttons = if draw { items.len() } else { 0 };
    for (i, (item, &x)) in items
        .iter()
        .zip(button_xs(items.len()))
        .take(n_buttons)
        .enumerate()
    {
        let color = if i == sel { YELLOW } else { LIGHT };
        v.push(text(
            t(&menus.item_text(item), language),
            color,
            x,
            225,
            Align::Center,
        ));
    }
    let footer = |text: String, x, align| Element::Text {
        text,
        font: lmf_text::BIG_FONT,
        color: WHITE,
        x,
        y: 462,
        align,
    };
    // `"%s/%s"` with *Left* and *Right*.
    v.push(footer(
        format!("{}/{}", t("Left", language), t("Right", language)),
        30,
        Align::Left,
    ));
    v.push(footer(t("Enter - Select", language), 610, Align::Right));
    v
}

/// The *Sign for Team* question (or *Skip to Next Season?*, `FUN_1004e9f0`, the same drawing).
pub fn in_signature(menus: &Menus) -> bool {
    menus.screen == frontend::EMAIL
        && menus.box_.is_some_and(|c| {
            matches!(
                c.action,
                frontend::BoxAction::SignTeam | frontend::BoxAction::SkipSeason
            )
        })
}

/// The *Sign for Team* question (`DrawSignForTeamConfirm`, called by `DrawMailScreen` instead of
/// the letter).
pub fn signature_scene(menus: &Menus) -> Vec<Element> {
    let language = menus.options.language;
    let i = (language as usize).min(5);
    let font = lmf_text::EMAIL_FONT;
    let text = |text: String, color, x, y, align| Element::Text {
        text,
        font,
        color,
        x,
        y,
        align,
    };
    let sim = menus.box_.is_some_and(|c| c.affirmative);
    let color = |highlight: bool| if highlight { YELLOW } else { READ };
    vec![
        text(t("E-mail", language), WHITE, 130, 42, Align::Left),
        text(
            if menus
                .box_
                .is_some_and(|c| c.action == frontend::BoxAction::SkipSeason)
            {
                t("Skip to Next Season?", language)
            } else {
                format!(
                    "{} - {}",
                    t("Sign for Team", language),
                    t("Are You Sure? ", language)
                )
            },
            LIGHT,
            320,
            100,
            Align::Center,
        ),
        text(
            frontend::SIM_CONFIRMATION[i].to_string(),
            color(sim),
            225,
            160,
            Align::Center,
        ),
        text(
            frontend::CONFIRMATION_NO[i].to_string(),
            color(!sim),
            415,
            160,
            Align::Center,
        ),
        Element::Text {
            text: t("Enter - Select", language),
            font: lmf_text::BIG_FONT,
            color: WHITE,
            x: 610,
            y: 462,
            align: Align::Right,
        },
    ]
}

/// The blink clock after `dt` seconds (goes back to 0 above 0.5 s).
pub fn advance_clock(clock: f32, dt: f32) -> f32 {
    let r = clock + dt;
    if r > BLINK_LIST.1 {
        0.0
    } else {
        r
    }
}


/// A piece of the inbox (the `i`-th of the scene).
#[derive(Component, Debug, Clone, Copy)]
pub struct EmailPiece(pub usize);

/// What the system keeps between frames.
#[derive(Default)]
pub struct EmailState {
    table: Option<Option<CarTable>>,
    texts: HashMap<(String, u8), (Handle<Image>, Vec2)>,
    sprites: HashMap<&'static str, Option<(Handle<Image>, Vec2)>>,
    arrows: HashMap<bool, Handle<Image>>,
    clock: f32,
    /// (number of e-mails, selected, first visible) of the previous frame, for the log.
    seen: Option<(usize, usize, usize)>,
    /// The letters of the `.dll` (read once).
    cards: Option<Option<Cards>>,
    /// The open e-mail (its index) and the button of the previous frame, for the log.
    open: Option<(usize, usize)>,
    /// The open letter (selected, class, team): when it changes, the curtain restarts.
    card: Option<(usize, u8, u8)>,
    /// The curtain of each line of the letter ([`advance_curtain`]).
    curtain: [f32; frontend::CARD_LINES],
    /// Is the letter still appearing?
    appearing: bool,
    /// The *Sign for Team* question open (and whether it is on *Yes*), for the log.
    signature: Option<bool>,
}

/// Is the e-mail on screen: the inbox (9) or an open e-mail (12)? Neither has the title of the
/// menus.
pub fn in_input_box(menus: &Menus) -> bool {
    menus.screen == frontend::EMAIL_LIST || menus.screen == frontend::EMAIL
}

fn image(l: u32, a: u32, rgba: Vec<u8>, images: &mut Assets<Image>) -> Handle<Image> {
    images.add(Image::new(
        Extent3d {
            width: l.max(1),
            height: a.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        if rgba.is_empty() { vec![0; 4] } else { rgba },
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ))
}

/// The filled arrow, white, in a square of 16 (the tint gives the colour).
fn arrow_image(to_top: bool, images: &mut Assets<Image>) -> Handle<Image> {
    const L: u32 = 16;
    let mut rgba = vec![0u8; (L * L * 4) as usize];
    for y in 0..L {
        // The width of the line grows from the tip to the base.
        let from_tip = if to_top { y } else { L - 1 - y };
        let half = (from_tip as f32 + 1.0) * 0.5;
        for x in 0..L {
            if (x as f32 + 0.5 - L as f32 / 2.0).abs() <= half {
                let o = ((y * L + x) * 4) as usize;
                rgba[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    image(L, L, rgba, images)
}

/// The drawing of the inbox in Bevy: places the pieces of [`scene`].
#[allow(clippy::too_many_arguments)]
pub fn draw_email(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    game: Res<Game>,
    time: Res<Time>,
    backgrounds: Option<Res<Backgrounds>>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root_dir: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<(&EmailPiece, &mut Node, &mut Visibility, &mut ImageNode)>,
    mut state: Local<EmailState>,
) {
    let menus = &frontend.0.menus;
    // The *End of Season* notice ([`crate::trophies`]) covers the inbox.
    let no_9 = in_input_box(menus)
        && menus.end_of_season_notice.is_none()
        && (menus.box_.is_none() || in_signature(menus));
    if pieces.is_empty() {
        if let Some(r) = root_dir.iter().next() {
            for i in 0..PIECES {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        Visibility::Hidden,
                        EmailPiece(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    if !no_9 {
        if state.signature.take().is_some() {
            println!("e-mail: the question closed (screen {})", menus.screen);
        }
        if state.seen.take().is_some() {
            println!("e-mail: left the inbox");
        }
        for (_, _, mut vis, _) in pieces.iter_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let root = game.runtime.root.clone();
    let table = state
        .table
        .get_or_insert_with(|| {
            let dll = root.join("Bin").join("frontend.dll");
            match CarTable::open(&dll) {
                Ok(t) => Some(t),
                Err(e) => {
                    println!(
                        "e-mail: no car table ({}: {e}) — teams without a name",
                        dll.display()
                    );
                    None
                }
            }
        })
        .clone();
    let cards = state
        .cards
        .get_or_insert_with(|| {
            let dll = root.join("Bin").join("frontend.dll");
            let c = std::fs::read(&dll).ok().and_then(|b| dll_cards(&b));
            println!(
                "e-mail: offer letters of the .dll: {}",
                c.as_ref().map_or(0, Vec::len)
            );
            c
        })
        .clone();
    let c = &menus.campaign;
    if menus.screen == frontend::EMAIL {
        if state.seen.take().is_some() {
            println!("e-mail: left the inbox");
        }
        if in_signature(menus) {
            let sim = menus.box_.is_some_and(|c| c.affirmative);
            if state.signature != Some(sim) {
                println!(
                    "e-mail: Sign for Team - Are You Sure? — {}",
                    if sim { "Yes" } else { "No" }
                );
                state.signature = Some(sim);
            }
            let scene = signature_scene(menus);
            let Some(fonts) = fonts else { return };
            put_pieces(
                &scene,
                backgrounds.as_deref(),
                &fonts,
                &window,
                &mut images,
                &mut pieces,
                &mut state,
            );
            return;
        }
        if state.signature.take().is_some() {
            println!("e-mail: the question closed (screen {})", menus.screen);
        }
        let Some(e) = c.current_email() else { return };
        let body = email_body(
            e,
            cards.as_ref(),
            table.as_ref(),
            &menus.player_name,
            menus.options.language,
        );
        let button = menus.block().selected;
        // The letter restarts when it changes (opened from the list; signing replaces the offer by
        // *Welcome Aboard!*).
        let card = (c.selected, e.class, e.team);
        if card_changed(state.card, card) {
            state.card = Some(card);
            state.curtain = [1.0; frontend::CARD_LINES];
            state.appearing = true;
            println!(
                "e-mail: opened {} — class {}, {}, letter {:?}, {} lines {:?}",
                c.selected,
                e.class,
                team_name(table.as_ref(), e.team),
                e.model,
                body.len(),
                body
            );
        }
        if state.open != Some((c.selected, button)) {
            let items = menus.items();
            println!(
                "e-mail: button {} of {:?}",
                button,
                items
                    .iter()
                    .map(|i| menus.item_text(i))
                    .collect::<Vec<_>>()
            );
            state.open = Some((c.selected, button));
        }
        let still = advance_curtain(&mut state.curtain, body.len(), time.delta_secs());
        if state.appearing && !still {
            println!("e-mail: the letter finished appearing");
        }
        state.appearing = still;
        let scene = open_scene(menus, table.as_ref(), &body, &state.curtain);
        let Some(fonts) = fonts else { return };
        put_pieces(
            &scene,
            backgrounds.as_deref(),
            &fonts,
            &window,
            &mut images,
            &mut pieces,
            &mut state,
        );
        return;
    }
    if state.open.take().is_some() {
        println!("e-mail: closed the e-mail");
    }
    state.card = None;
    let now = (c.emails.len(), c.selected, c.first_visible);
    if state.seen != Some(now) {
        if state.seen.is_none() {
            state.clock = 0.0;
            println!(
                "e-mail: entered — {} e-mails {:?}, the player's team {}, new season sentence {}",
                c.emails.len(),
                c.emails
                    .iter()
                    .map(|e| (e.class, team_name(table.as_ref(), e.team), e.subject.clone(), e.read))
                    .collect::<Vec<_>>(),
                c.player_team,
                show_new_season(menus)
            );
        }
        println!(
            "e-mail: selected {} (first visible {})",
            c.selected, c.first_visible
        );
        state.seen = Some(now);
    }
    state.clock = advance_clock(state.clock, time.delta_secs());

    let Some(fonts) = fonts else { return };
    let scene = scene(menus, table.as_ref(), state.clock);
    put_pieces(
        &scene,
        backgrounds.as_deref(),
        &fonts,
        &window,
        &mut images,
        &mut pieces,
        &mut state,
    );
}

/// A white pixel, to stretch (the tint gives the colour).
fn pixel(state: &mut EmailState, images: &mut Assets<Image>) -> Handle<Image> {
    state
        .texts
        .entry(("\u{0}pixel".into(), 0))
        .or_insert_with(|| (image(1, 1, vec![255; 4], images), Vec2::ONE))
        .0
        .clone()
}

/// Sets up the pieces with the `scene` (one piece per element; the rest stay hidden).
fn put_pieces(
    scene: &[Element],
    backgrounds: Option<&Backgrounds>,
    fonts: &MenuFonts,
    window: &Query<&Window, With<bevy::window::PrimaryWindow>>,
    images: &mut Assets<Image>,
    pieces: &mut Query<(&EmailPiece, &mut Node, &mut Visibility, &mut ImageNode)>,
    state: &mut EmailState,
) {
    let Some(w) = window.iter().next() else {
        return;
    };
    let factor = menus_area(w)[1] / 480.0;
    for (piece, mut node, mut vis, mut img) in pieces.iter_mut() {
        let Some(el) = scene.get(piece.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        // (x, y, w, h, image, colour); `crop` = the visible part of the image.
        let mut crop = None;
        let (x, y, l, a, h, color) = match el {
            Element::Reveal {
                text,
                color,
                x,
                y,
                from,
                ..
            } => {
                let key = (text.clone(), lmf_text::EMAIL_FONT);
                if !state.texts.contains_key(&key) {
                    let Some(f) = fonts.font(lmf_text::EMAIL_FONT) else {
                        continue;
                    };
                    let b = lmf_text::draw_block(
                        f,
                        &[Line::full(text.clone())],
                        [1.0; 3],
                        false,
                        None,
                    );
                    let h = image(b.width, b.height, b.rgba, images);
                    state.texts.insert(
                        key.clone(),
                        (h, Vec2::new(b.width as f32, b.height as f32)),
                    );
                }
                let (h, s) = state.texts[&key].clone();
                // Only what is before the curtain is visible (the lines of the letter do not go
                // past its end).
                let vis = ((*from - *x) as f32).clamp(0.0, s.x);
                crop = Some(Rect::new(0.0, 0.0, vis, s.y));
                (*x as f32, *y as f32, vis, s.y, h, *color)
            }
            Element::Text {
                text,
                font,
                color,
                x,
                y,
                align,
            } => {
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
                    let h = image(b.width, b.height, b.rgba, images);
                    state.texts.insert(
                        key.clone(),
                        (h, Vec2::new(b.width as f32, b.height as f32)),
                    );
                }
                let (h, s) = state.texts[&key].clone();
                let x = match align {
                    Align::Left => *x as f32,
                    // `FUN_100111f0`: `x − width / 2` (integer division).
                    Align::Center => (*x - s.x as i32 / 2) as f32,
                    Align::Right => *x as f32 - s.x,
                };
                (x, *y as f32, s.x, s.y, h, *color)
            }
            Element::Sprite { name, x, y } => {
                let Some(backgrounds) = backgrounds else { continue };
                let s = state
                    .sprites
                    .entry(*name)
                    .or_insert_with(|| {
                        let package = backgrounds.package()?;
                        let name = sprite_per_name(name)?.name;
                        let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
                        let (l, a) = (img.width(), img.height());
                        let mut rgba = img.to_rgba8(ChannelOrder::Rgb);
                        for px in rgba.chunks_exact_mut(4) {
                            px[3] = if px[0] < 8 && px[1] < 4 && px[2] < 8 {
                                0
                            } else {
                                255
                            };
                        }
                        Some((image(l, a, rgba, images), Vec2::new(l as f32, a as f32)))
                    })
                    .clone();
                let Some((h, s)) = s else { continue };
                (*x as f32, *y as f32, s.x, s.y, h, WHITE)
            }
            Element::Arrow {
                to_top,
                x,
                y,
                l,
                a,
            } => {
                let h = state
                    .arrows
                    .entry(*to_top)
                    .or_insert_with(|| arrow_image(*to_top, images))
                    .clone();
                (*x as f32, *y as f32, *l as f32, *a as f32, h, LIGHT)
            }
            Element::Cursor { after_of, x, y } => {
                let Some(f) = fonts.font(lmf_text::EMAIL_FONT) else {
                    continue;
                };
                let height = (f.height * 3 / 4) as f32;
                (
                    (*x + f.width(after_of) + 5) as f32,
                    *y as f32,
                    1.0,
                    height,
                    pixel(state, images),
                    LIGHT,
                )
            }
        };
        if l <= 0.0 || a <= 0.0 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        if img.image != h {
            img.image = h;
        }
        if img.rect != crop {
            img.rect = crop;
        }
        let ink = Color::srgb_u8(color[0], color[1], color[2]);
        if img.color != ink {
            img.color = ink;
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
    use lm24_engine::frontend::Input;

    fn menus_in_box() -> Menus {
        let mut m = Menus::default();
        // Empty career: *New* does not call FUN_100201c0 (FUN_1004c660 case 0); the offers are born
        // at the profile start (FUN_1001c7e0, frontend_init 0x10019b87), which runs it in both
        // careers.
        m.campaign.profile_start(&mut m.game.attract_prng);
        m.go_to(frontend::CHAMPIONSHIP);
        m.mut_block().selected = 0;
        m.run_step(Input::Confirm); // New Endurance → 28 (FUN_1004c660)
        m.go_to(frontend::EMAIL_LIST);
        m
    }

    fn texts(c: &[Element]) -> Vec<(String, [u8; 3], i32, i32)> {
        c.iter()
            .filter_map(|e| match e {
                Element::Text {
                    text, color, x, y, ..
                } => Some((text.clone(), *color, *x, *y)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn top_arrow_stays_in_y_measured() {
        let mut m = menus_in_box();
        m.campaign.emails = (0..8)
            .map(|i| frontend::Email {
                team: i,
                ..Default::default()
            })
            .collect();
        m.campaign.first_visible = 1;
        let c = scene(&m, None, 0.0);
        assert!(c.iter().any(|e| matches!(
            e,
            Element::Arrow {
                to_top: true,
                x: 153,
                y: 70,
                ..
            }
        )));
        assert!(c.iter().any(|e| matches!(
            e,
            Element::Arrow {
                to_top: false,
                x: 153,
                y: 183,
                ..
            }
        )));
    }

    #[test]
    fn list_not_from_lap() {
        let mut m = menus_in_box();
        m.campaign.emails = (0..7)
            .map(|i| frontend::Email {
                team: i,
                ..Default::default()
            })
            .collect();
        m.campaign.first_visible = 1;
        let c = scene(&m, None, 0.0);
        let sprites = c
            .iter()
            .filter(|e| matches!(e, Element::Sprite { .. }))
            .count();
        assert_eq!(sprites, 6);
        let teams: Vec<String> = texts(&c)
            .into_iter()
            .filter(|t| t.2 == 172)
            .map(|t| t.0)
            .collect();
        assert_eq!(
            teams,
            (1..7).map(|i| team_name(None, i)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn new_season_box_has_two_offers_and_blinks() {
        let m = menus_in_box();
        let c = scene(&m, None, 0.0);
        let tx = texts(&c);
        assert_eq!(tx[0], ("E-mail".into(), WHITE, 130, 42));
        assert_eq!(tx[1], ("Team 49".into(), YELLOW, 172, 75));
        assert_eq!(tx[2], ("GT2 Offer".into(), YELLOW, 360, 75));
        assert_eq!(tx[3], ("Team 45".into(), LIGHT, 172, 93));
        assert!(c.contains(&Element::Sprite {
            name: "envc.f24",
            x: 150,
            y: 75
        }));
        assert!(tx
            .iter()
            .any(|t| t.0 == "Press Enter to read highlighted message."
                && t.2 == 130
                && t.3 == 225));
        assert!(
            !tx.iter().any(|t| t.0.starts_with("New Season")),
            "before 0.25 s there is no sentence"
        );
        assert!(!c.iter().any(|e| matches!(e, Element::Arrow { .. })));
        let c = scene(&m, None, 0.30);
        assert!(texts(&c).contains(&("New Season, Sign for Team!".into(), YELLOW, 130, 210)));
        assert!(c
            .iter()
            .any(|e| matches!(e, Element::Cursor { x: 130, y: 225, .. })));
        assert!(texts(&c).contains(&("Up/Down - Cycle".into(), WHITE, 30, 462)));
        assert!(texts(&c).contains(&("Enter - Select".into(), WHITE, 610, 462)));
        assert_eq!(advance_clock(0.45, 0.1), 0.0);
        assert!((advance_clock(0.3, 0.1) - 0.4).abs() < 1e-6);
        let c = scene(&m, None, 0.20);
        assert!(!c.iter().any(|e| matches!(e, Element::Cursor { .. })));
        let c = scene(&m, None, advance_clock(0.45, 0.1));
        assert!(!c.iter().any(|e| matches!(e, Element::Cursor { .. })));
    }

    #[test]
    fn with_team_has_no_sentence_and_read_stay_gray_and_has_arrows() {
        let mut m = menus_in_box();
        m.campaign.player_team = 0x31;
        m.campaign.emails[1].read = true;
        let tx = texts(&scene(&m, None, 0.6));
        assert!(!tx.iter().any(|t| t.0.starts_with("New Season")));
        assert_eq!(tx[3].1, READ);
        let e = m.campaign.emails[0].clone();
        m.campaign.emails = vec![e; 8];
        m.campaign.selected = 7;
        m.campaign.hit_scroll();
        let c = scene(&m, None, 0.0);
        assert!(c.iter().any(|e| matches!(
            e,
            Element::Arrow {
                to_top: true,
                ..
            }
        )));
        assert!(!c.iter().any(|e| matches!(
            e,
            Element::Arrow {
                to_top: false,
                ..
            }
        )));
        assert_eq!(
            c.iter()
                .filter(|e| matches!(e, Element::Sprite { .. }))
                .count(),
            6
        );
    }

    fn menus_in_open_email() -> Menus {
        let mut m = menus_in_box();
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, frontend::EMAIL);
        m
    }

    #[test]
    fn curtain_restarts_when_card_changes() {
        assert!(card_changed(None, (0, 6, 1)));
        assert!(!card_changed(Some((0, 6, 1)), (0, 6, 1)));
        assert!(card_changed(Some((0, 6, 1)), (0, 1, 1)));
    }

    #[test]
    fn card_does_not_show_lines_without_curtain() {
        let m = menus_in_open_email();
        let body: Vec<String> = (0..7).map(|i| format!("line {i}")).collect();
        let c = open_scene(&m, None, &body, &[0.0; 5]);
        let n = texts(&c)
            .iter()
            .filter(|t| t.0.starts_with("line"))
            .count();
        assert_eq!(n, frontend::CARD_LINES);
    }

    #[test]
    fn classes_without_buttons_in_1004ed60_not_draw() {
        for c in [0u8, 1, 2, 3, 4, 6, 8, 9, 10, 15] {
            assert!(draw_buttons(c), "class {c}");
        }
        for c in [5u8, 7, 16, 20] {
            assert!(!draw_buttons(c), "class {c}");
        }
        let mut m = menus_in_open_email();
        let s = m.campaign.selected;
        m.campaign.emails[s].class = 5;
        let c = open_scene(&m, None, &[], &[0.0; 5]);
        assert!(!c
            .iter()
            .any(|e| matches!(e, Element::Text { y: 225, .. })));
    }

    #[test]
    fn open_email_does_not_draw_list_footer() {
        let m = menus_in_open_email();
        let tx = texts(&open_scene(&m, None, &[], &[0.0; 5]));
        assert!(!tx.iter().any(|t| t.0 == "Up/Down - Cycle"));
        assert!(tx.iter().any(|t| t.0 == "Left/Right"));
        assert!(tx.iter().any(|t| t.0 == "Enter - Select"));
    }

    #[test]
    fn open_email_has_card_three_buttons_and_footer_left_right() {
        let mut m = menus_in_open_email();
        let body = vec!["First line".to_string(), " second".to_string()];
        let c = open_scene(&m, None, &body, &[0.0; 5]);
        let tx = texts(&c);
        assert_eq!(tx[0], ("E-mail".into(), WHITE, 130, 42));
        assert!(c.contains(&Element::Sprite {
            name: "envo.f24",
            x: 150,
            y: 75
        }));
        assert_eq!(
            tx[1],
            ("Team 49".into(), WHITE, 172, 75),
            "without a table: Team <n> (0x31 = 49)"
        );
        assert_eq!(tx[2], ("First line".into(), READ, 150, 95));
        assert_eq!(tx[3], (" second".into(), READ, 146, 113));
        assert_eq!(tx[4], ("Sign for Team".into(), YELLOW, 190, 225));
        assert_eq!(tx[5], ("View Car".into(), LIGHT, 330, 225));
        assert_eq!(tx[6], ("Back".into(), LIGHT, 470, 225));
        assert!(c.iter().any(|e| matches!(
            e,
            Element::Text {
                align: Align::Center,
                y: 225,
                ..
            }
        )));
        assert_eq!(tx[7], ("Left/Right".into(), WHITE, 30, 462));
        assert_eq!(tx[8], ("Enter - Select".into(), WHITE, 610, 462));
        assert!(
            !c.iter().any(|e| matches!(e, Element::Reveal { .. })),
            "curtain fully open"
        );
        m.run_step(Input::Right);
        let tx = texts(&open_scene(&m, None, &body, &[0.0; 5]));
        assert_eq!((tx[4].1, tx[5].1), (LIGHT, YELLOW));
    }

    #[test]
    fn curtain_uncovers_each_line_in_one_second_one_after_of_other() {
        let m = menus_in_open_email();
        let body = vec!["a".to_string(), "b".to_string()];
        let mut t = [1.0; frontend::CARD_LINES];
        let c = open_scene(&m, None, &body, &t);
        let reveal = |text: &str, x, y, from| Element::Reveal {
            text: text.into(),
            color: READ,
            x,
            y,
            from,
            until: 500,
        };
        assert!(c.contains(&reveal("a", 150, 95, 150)));
        assert!(c.contains(&reveal("b", 146, 113, 150)));
        let c = open_scene(&m, None, &body, &[0.5, 1.0, 1.0, 1.0, 1.0]);
        assert!(c.contains(&reveal("a", 150, 95, 325)));
        assert!(advance_curtain(&mut t, 2, 0.5));
        assert_eq!((t[0], t[1]), (0.5, 1.0), "the 2nd waits for the 1st");
        assert!(advance_curtain(&mut t, 2, 0.45));
        assert!((t[0] - 0.05).abs() < 1e-6 && (t[1] - 0.55).abs() < 1e-6);
        assert!(advance_curtain(&mut t, 2, 0.5));
        assert_eq!(t[0], 0.0);
        assert!(!advance_curtain(&mut t, 2, 0.1), "finished");
        assert!(
            !advance_curtain(&mut t, 0, 0.1),
            "without lines there is no curtain"
        );
    }

    #[test]
    fn frontend_real_dll_cards_and_offer_body() {
        let path =
            std::path::Path::new(r"C:\Infogrames Games\Le Mans 24 Hours\Bin\frontend.dll");
        let Ok(b) = std::fs::read(path) else {
            return;
        };
        let cards = dll_cards(&b).expect("the 110 letters");
        assert_eq!(cards.len(), 110);
        for (k, c) in cards.iter().enumerate().take(37) {
            assert!(c[0].contains('#') && c[0].contains('%'), "letter {k}");
        }
        assert!(cards[21][0].contains("Le Mans 24 Hour"));
        assert!(cards[40][0].starts_with("^ is now signed"));
        assert_eq!(cards[41][0], "Welcome to #!");
        assert!(cards[100][0].starts_with("Congratulations on winning the Le Mans 24 Hour race"));
        assert!(cards[104][0].starts_with("Congratulations on winning the GT1 Championship"));
        assert!(cards[93][0] == "Welcome to #!");
        assert!(cards.iter().all(|c| c.iter().all(|t| !t.is_empty())));
        let cheat = frontend::Email {
            class: 14,
            team: 0x51,
            model: Some(100),
            ..Default::default()
        };
        assert!(!email_body(&cheat, Some(&cards), None, "DUKE", 0).is_empty());
        let lm = frontend::Email {
            class: 1,
            team: 49,
            model: Some(41),
            ..Default::default()
        };
        assert_eq!(
            email_body(&lm, Some(&cards), None, "DUKE", 5),
            ["Bem-vindo à Team 49!"]
        );
        let mut m = menus_in_box();
        m.player_name = "DUKE".into();
        let mut e = m.campaign.emails[0].clone();
        e.model = Some(6);
        let l = email_body(&e, Some(&cards), None, "DUKE", 0);
        println!("letter 6: {l:?}");
        assert!(l[0].starts_with("Team 49 would like"));
        assert!(l.concat().contains("GT2"));
        assert!(l
            .iter()
            .all(|x| x.chars().count() <= frontend::CARD_COLUMNS));
    }

    #[test]
    fn question_sign_for_team_begins_in_in_and_swap_with_arrows() {
        let mut m = menus_in_open_email();
        m.run_step(Input::Confirm); // Sign for Team
        assert!(in_signature(&m));
        assert!(in_input_box(&m));
        assert_eq!(
            crate::menus::menu_notice(&m),
            None,
            "without the generic text"
        );
        let c = signature_scene(&m);
        let tx = texts(&c);
        assert_eq!(tx[0], ("E-mail".into(), WHITE, 130, 42));
        assert_eq!(
            tx[1],
            ("Sign for Team - Are You Sure? ".into(), LIGHT, 320, 100)
        );
        assert_eq!(tx[2], ("Yes".into(), READ, 225, 160));
        assert_eq!(tx[3], ("No".into(), YELLOW, 415, 160));
        assert_eq!(tx[4], ("Enter - Select".into(), WHITE, 610, 462));
        assert_eq!(tx.len(), 5, "no envelope, letter, buttons nor Left/Right");
        assert!(c[1..4].iter().all(|e| matches!(
            e,
            Element::Text {
                align: Align::Center,
                ..
            }
        )));
        m.run_step(Input::Right);
        assert_eq!(texts(&signature_scene(&m))[2].1, YELLOW);
        m.run_step(Input::Right);
        assert_eq!(texts(&signature_scene(&m))[3].1, YELLOW);
        m.run_step(Input::Confirm);
        assert!(!in_signature(&m));
        assert_eq!(m.screen, frontend::EMAIL);
    }
}
